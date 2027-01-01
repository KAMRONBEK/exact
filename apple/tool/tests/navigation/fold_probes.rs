use std::fs;
use std::path::{Path, PathBuf};

fn scroll_methods() -> String {
    let reader = include_str!("../../../list-placement/ReadingPosition.swift");
    let extents = include_str!("../../../scroll/ScrollExtents.swift");
    let applier = include_str!("../../../swift/Applier.swift");
    let layer = applier
        .lines()
        .find(|line| line.contains("func mountedLayer(") && line.contains("layers[id]"))
        .unwrap();
    let order = crate::applier_helpers::extract_applier_order_methods(applier);
    let dismissal = crate::applier_helpers::keyboard_dismissal();
    format!("{reader}\n{extents}\n{order}\nextension SessionView {{ {layer} }}\n{dismissal}\n")
}

/// Compile the production `ApplierApply.swift` + `FoldHost.swift` mount/reversal probe and its
/// paired W1 seeds forcing `instantFrame = false` and bypassing `applyFoldLayout`.
pub fn compile_applier_probe(
    tmp: &Path,
    root: &Path,
    sdk: &str,
    triple: &str,
    fold_path: &Path,
) -> (PathBuf, Vec<(PathBuf, &'static str, bool)>) {
    let applier_src = fs::read_to_string(root.join("apple/swift/ApplierApply.swift")).unwrap();
    let mount_path = root.join("apple/swift/ApplierMount.swift");
    let mount_src = fs::read_to_string(&mount_path).unwrap();
    let applier_path = tmp.join("ApplierApply.swift");
    let no_test_ids = root.join("apple/swift/NoTestIdentifiers.swift");
    let probe_path = root.join("apple/tool/tests/navigation/FoldApplierProbe.swift");
    let links_path = tmp.join("FoldLinks.swift");
    fs::write(&applier_path, &applier_src).unwrap();
    let applier = include_str!("../../../swift/Applier.swift");
    let placement = &applier[applier.find("  func placeLayer(").unwrap()
        ..applier.find("  private func childPositions<").unwrap()];
    let extents = scroll_methods();
    let hooks = exact_apple_tool::build::emit_fold_hooks(true, true);
    let style = include_str!("../../../swift/Style.swift");
    let border = &style[style.find("  @MainActor func scrollBorder(").unwrap()..];
    let (border, _) = border.split_once("\n#endif").unwrap();
    let resize = include_str!("../../../keyboard/FieldResize.swift");
    let frame = exact_apple_tool::build::frame_layer_hook(true, false);
    let joins = include_str!("../../../keyboard/LayoutAnimation.swift");
    fs::write(
        &links_path,
        format!("{hooks}\n{resize}\nextension SessionView {{\n{frame}\n{placement}}}\n{joins}\n{extents}\n{border}\n"),
    )
    .unwrap();

    let compile = |applier: &Path, mount: &Path, probe: &Path, out: &Path| {
        let res = std::process::Command::new("xcrun")
            .args(["--sdk", "iphonesimulator", "swiftc", "-parse-as-library"])
            .args(["-sdk", sdk, "-target", triple, "-swift-version", "5"])
            .arg("-whole-module-optimization")
            .args(["-DREPORTS", "-DVIEWPORT"])
            .args(["-DSCROLL", "-DTYPOGRAPHY", "-Xcc", "-DNATIVE_HINTS"])
            .arg("-I")
            .arg(tmp)
            .arg("-I")
            .arg(root.join("apple/include"))
            .arg("-import-objc-header")
            .arg(tmp.join("ProbeBridge.h"))
            .arg(root.join("apple/swift/Reports.swift"))
            .arg(root.join("apple/reveal/EndReveal.swift"))
            .arg(root.join("apple/list-placement/AppliedPlacement.swift"))
            .arg(root.join("apple/list-placement/ListPlacement.swift"))
            .arg(probe_path.with_file_name("FoldClock.swift"))
            .args([applier, mount, fold_path, &links_path, &no_test_ids, probe])
            .arg(tmp.join("stubs.o"))
            .arg("-o")
            .arg(out)
            .output()
            .expect("run swiftc");
        assert!(
            res.status.success(),
            "FoldApplierProbe swiftc failed:\n{}",
            String::from_utf8_lossy(&res.stderr)
        );
    };

    let base_bin = tmp.join("fold_applier_probe");
    compile(&applier_path, &mount_path, &probe_path, &base_bin);

    let mut seeds = Vec::new();
    for (name, old, new, expected) in [
        (
            "skip_width_reader",
            "resizedReaders[n.node] = readingPosition(n.node, resizing: true)",
            "",
            "width 867.0 showed row",
        ),
        (
            "size_hidden_list",
            "scroll.bounds.size != .zero, ",
            "",
            "hiding a list lost its place",
        ),
        (
            "skip_height_change",
            "|| old?.height != n.height",
            "|| false && old?.height != n.height",
            "a scroll to the top was undone at 600.0 + 0.0",
        ),
        (
            "skip_reader_capture",
            "resizedReaders[extent.node] == nil ? readingPosition(extent) : nil",
            "nil as ReadingPosition?",
            "reply growth moved the next row",
        ),
        (
            "skip_reader_restore",
            "for reader in readers { reader.restore(in: self) }",
            "_ = readers",
            "reply growth moved the next row",
        ),
        (
            "border_change",
            "if border != (whole ? 0 : scrollBorder(views[id]))",
            "if false",
            "border missed the port",
        ),
        (
            "border_child",
            "drawn.offsetBy(dx: -border, dy: -border)",
            "drawn.offsetBy(dx: 0, dy: 0)",
            "border missed a row",
        ),
        (
            "material_border",
            "let border = scrollBorder(parent)",
            "let border = scrollBorder(resolved)",
            "border missed a row",
        ),
        (
            "skip_field_place",
            "      placeField?()\n",
            "",
            "a taller port did not place its field again",
        ),
        (
            "style_moved_box",
            "emptyBox(n.node) || view.superview",
            "view.superview",
            "a box that only moved was styled again",
        ),
        (
            "style_moved_box_after_removal",
            "(removed.isEmpty || emptyBox(id))",
            "removed.isEmpty",
            "a removal styled a box that only moved again",
        ),
        (
            "leaf_rows_only",
            "sameChildren, let view = views[n.node]",
            "oldKids.isEmpty, sameChildren, let view = views[n.node]",
            "translation reconfigured 514 container rows",
        ),
        (
            "ignore_child_order",
            "sameChildren, let view = views[n.node]",
            "oldKids.count == children.count, let view = views[n.node]",
            "child order, row and caption edits need updates",
        ),
        (
            "skip_group_name",
            "&& (oldKids.isEmpty || !accessCustom.contains(n.node))",
            "",
            "translated group kept a stale name",
        ),
        (
            "vertical_rows_only",
            "old.x != n.x || old.y != n.y",
            "old.x == n.x && old.y != n.y",
            "side change reconfigured 514 direct rows",
        ),
        (
            "reuse_narrow_label",
            "old.width == n.width, old.height == n.height,",
            "old.height == n.height,",
            "the narrower label needs a content update",
        ),
        (
            "snap_owner",
            "joinLayout(self) { self.frameView(object, resolved) }",
            "self.frameView(object, resolved)",
            "rotation snapped to final width",
        ),
        (
            "snap_edit",
            "(publishesLayout(self) || joinsFieldResize(self))",
            "publishesLayout(self)",
            "edit snapped to final width",
        ),
        (
            "animate_ordinary_placement",
            "prevAnim && (publishesLayout(self) || joinsFieldResize(self)) && !whole",
            "prevAnim && !whole",
            "an ordinary placement inherited a rotation",
        ),
        (
            "snap_paint",
            "      joining(joins && !arriving.contains(id)) {\n        update(",
            "      do {\n        update(",
            "the paint left its button",
        ),
        (
            "fly_recycled_row",
            "var pending = movedChildren + replaced.flatMap { snapshot.children($0) }",
            "var pending = [UInt32]()",
            "a recycled row flew in from the old one",
        ),
        (
            "glide_moved_button",
            "      joining(joins && !arriving.contains(id)) {\n        update(",
            "      joining(joins) {\n        update(",
            "a moved button glided in from its old parent",
        ),
        (
            "glide_wrapper_paint",
            "movedChildren + replaced.flatMap { snapshot.children($0) }",
            "movedChildren",
            "a wrapper that gained a view let its child's paint glide",
        ),
        (
            "glide_nested_wrapper_paint",
            "if arriving.insert(id).inserted && views[id] == nil { pending += snapshot.children(id) }",
            "_ = arriving.insert(id)",
            "a wrapper that gained a view let its child's paint glide",
        ),
        (
            "grow_new_button",
            "if object.superview !== target { joinsLayout = false }",
            "",
            "a new button grew in from nothing",
        ),
        (
            "snap_arrangement_sync",
            "joining(joins) { syncArrangements(self, revision) }",
            "syncArrangements(self, revision)",
            "arrangement sync missed layout join",
        ),
        (
            "mount_clears_join",
            "    defer { joinsLayout = wasJoining }\n",
            "",
            "mount cleared arrangement layout join",
        ),
        (
            "fold_applier_seed_instant_frame",
            "let instantFrame = foldInstantFrame(self, id, object, target)",
            "let instantFrame = false",
            "fresh button animated from zero frame",
        ),
        (
            "fold_applier_seed_bypass_wrapper",
            "applyFoldLayout(self, enabled: prevAnim && !whole, frames: frames, replaced: replacedSet) {",
            "do {",
            "button never displayed intermediate presentation width during fold",
        ),
    ] {
        assert_eq!(
            applier_src.matches(old).count() + mount_src.matches(old).count(),
            1,
            "missing ApplierApply W1 anchor {old:?}"
        );
        let seed_path = tmp.join(format!("{name}.swift"));
        let out = tmp.join(name);
        if mount_src.contains(old) {
            fs::write(&seed_path, mount_src.replacen(old, new, 1)).unwrap();
            compile(&applier_path, &seed_path, &probe_path, &out);
        } else {
            fs::write(&seed_path, applier_src.replacen(old, new, 1)).unwrap();
            compile(&seed_path, &mount_path, &probe_path, &out);
        }
        // These fail before the probe needs the hinge.
        let any_ios = matches!(name, "skip_width_reader" | "skip_height_change");
        seeds.push((out, expected, !any_ios));
    }
    let links = fs::read_to_string(&links_path).unwrap();
    for (name, old, new, expected) in [
        (
            "keep_scrolled_reader",
            "revealing || old.scrolledAway ||",
            "revealing ||",
            "a scroll to the top was undone at 480.0 + 0.0",
        ),
        (
            "keep_reader_before_growth",
            "    if let saved { return saved }",
            "    if resizing, let saved { return saved }",
            "a scroll to the top was undone at 480.0 + 200.0",
        ),
        (
            "keep_revealed_reader",
            "if let old = saved, revealing ||",
            "if let old = saved, !revealing,",
            "a width change undid an animated scroll",
        ),
        (
            "keep_replaced_reader",
            " || !old.holdsRow(in: self)",
            "",
            "width 382.0 showed row 71",
        ),
        (
            "lose_shorter_row",
            "resizing ? max(row.top, pixel - box.height) : row.top",
            "row.top",
            "a shorter row left the top edge",
        ),
        (
            "keep_panned_reader",
            "scroll.panGestureRecognizer.addTarget(self, action: #selector(cancel))",
            "",
            "a pan kept the old row",
        ),
        (
            "keep_reader",
            "DispatchQueue.main.asyncAfter(deadline: .now() + 1) { [weak self] in self?.cancel() }",
            "",
            "the reading position outlived the fold",
        ),
        (
            "forget_first_reader",
            "    if let saved { return saved }",
            "",
            "the longer row lost its reading point",
        ),
    ] {
        assert_eq!(
            links.matches(old).count(),
            1,
            "missing reader anchor {old:?}"
        );
        fs::write(&links_path, links.replacen(old, new, 1)).unwrap();
        let out = tmp.join(name);
        compile(&applier_path, &mount_path, &probe_path, &out);
        // UIKit names a scroll animation since iOS 17.4.
        seeds.push((out, expected, name == "keep_revealed_reader"));
    }
    fs::write(&links_path, links).unwrap();
    // Also verify omitting the reversal apply or disabling its animation fails FoldApplierProbe.
    let probe_src = fs::read_to_string(&probe_path).unwrap();
    for (name, old, new, expected) in [
        (
            "explicit_strip_height",
            "width: 840, height: 0",
            "width: 840, height: 183.390625",
            "strip gained travel from pixel alignment",
        ),
        (
            "fold_applier_seed_skip_reverse",
            "sendFold(active: false)\n    _ = try! hostView.apply(r3)",
            "sendFold(active: false)",
            "button never displayed increasing intermediate width during reversal",
        ),
        (
            "fold_applier_seed_unanimated_reverse",
            "sendFold(active: false)\n    _ = try! hostView.apply(r3)",
            "sendFold(active: false)\n    UIView.performWithoutAnimation { _ = try! hostView.apply(r3) }",
            "button never displayed increasing intermediate width during reversal",
        ),
    ] {
        assert_eq!(
            probe_src.matches(old).count(),
            1,
            "missing FoldApplierProbe anchor {old:?}"
        );
        let seed_probe = tmp.join(format!("{name}.swift"));
        fs::write(&seed_probe, probe_src.replacen(old, new, 1)).unwrap();
        let out = tmp.join(name);
        compile(&applier_path, &mount_path, &seed_probe, &out);
        seeds.push((out, expected, true));
    }
    (base_bin, seeds)
}

/// Prepare `Scene.h`, `Bridge.h`, `ProbeBridge.h`, and `stubs.o` for fold simulator probes.
pub fn prepare_fold_bridge(dir: &Path, root: &Path, sdk: &str, triple: &str) -> PathBuf {
    let scene_h = dir.join("Scene.h");
    fs::write(&scene_h, exact_scene::NATIVE_C_HEADER).unwrap();
    let bridge_h = dir.join("Bridge.h");
    fs::write(&bridge_h, "#include \"Session.h\"\n").unwrap();

    // Stub C symbols referenced by Session.h / FoldHost.swift / Viewport.swift so the simulator
    // binary links cleanly against the real Session.h C ABI layout without needing the full app.
    let stubs_c = dir.join("stubs.c");
    fs::write(
        &stubs_c,
        concat!(
            r#"
#define NATIVE_HINTS 1
#include "Session.h"
#include <string.h>

bool exact_session_open(void *s, const uint8_t *url, size_t len) { return false; }

static ExactViewportSample g_last_sample;
static int g_sample_calls = 0;
static int32_t g_sample_result = 1;
static int g_insets_calls = 0;
static ExactColumnRect g_cols[4];
static size_t g_col_count = 0;

int32_t exact_session_resize_with_insets(void *s, float w, float h, float font, ExactSafeAreaInsets insets) {
    (void)s; (void)w; (void)h; (void)font; (void)insets;
    g_insets_calls++;
    return 1;
}

int32_t exact_session_resize_placed(void *s, const ExactViewportSample *sample, float gap) {
    (void)s;
    if (!sample || gap < 0 || gap > sample->keyboard_height) return -1;
    g_last_sample = *sample;
    g_sample_calls++;
    return g_sample_result;
}

void probe_set_sample_result(int32_t r) { g_sample_result = r; }

bool exact_session_scrolled(void *s, uint64_t session, uint32_t generation,
                            const ExactSceneTarget *target, double y, double maximum,
                            bool completed) { return true; }
bool exact_session_scroll_quiet(void *s, uint32_t id, double *lo, double *hi) { return false; }
void exact_session_scroll_interactive(void *s, bool active) {}
void exact_session_take_renewed(void *s, void *context, void (*emit)(void *, uint32_t)) {}

"#,
            include_str!("OwnerProbe.c"),
            r#"
bool exact_session_viewport_cover(void *s) {
    (void)s;
    return g_cover;
}

size_t exact_session_column_rects(void *s, ExactColumnRect *out, size_t cap) {
    (void)s;
    size_t n = g_col_count < cap ? g_col_count : cap;
    for (size_t i = 0; i < n; i++) out[i] = g_cols[i];
    return n;
}

void probe_set_column_rects(const ExactColumnRect *cols, size_t count) {
    g_col_count = count < 4 ? count : 4;
    for (size_t i = 0; i < g_col_count; i++) g_cols[i] = cols[i];
}

int probe_sample_calls(void) { return g_sample_calls; }
int probe_insets_calls(void) { return g_insets_calls; }
ExactViewportSample probe_last_sample(void) { return g_last_sample; }
"#
        ),
    )
    .unwrap();
    let stubs_o = dir.join("stubs.o");
    let clang_out = std::process::Command::new("xcrun")
        .args([
            "--sdk",
            "iphonesimulator",
            "clang",
            "-c",
            "-target",
            triple,
            "-isysroot",
            sdk,
            "-I",
            dir.to_str().unwrap(),
            "-I",
            root.join("apple/include").to_str().unwrap(),
            stubs_c.to_str().unwrap(),
            "-o",
            stubs_o.to_str().unwrap(),
        ])
        .output()
        .expect("clang stubs.c");
    assert!(
        clang_out.status.success(),
        "clang stubs.c failed:\n{}",
        String::from_utf8_lossy(&clang_out.stderr)
    );

    let probe_h = dir.join("ProbeBridge.h");
    fs::write(&probe_h, include_str!("OwnerProbe.h")).unwrap();
    stubs_o
}

/// Compile the production `ApplierApply` + `FoldHost` + `Button` + `NativeAppearance` +
/// `TextStyle` + `ButtonSymbol` + `GlassHost` + `HatchHost` probe and its paired W1 seeds for
/// fold/resize stability of configured and plain hatched buttons.
pub fn compile_button_hatch_fold_probe(
    tmp: &Path,
    root: &Path,
    sdk: &str,
    triple: &str,
    fold_path: &Path,
) -> (PathBuf, Vec<(PathBuf, &'static str, bool)>) {
    let applier_src = fs::read_to_string(root.join("apple/swift/ApplierApply.swift")).unwrap();
    let mount_path = root.join("apple/swift/ApplierMount.swift");
    let applier_path = tmp.join("ButtonFoldApplierApply.swift");
    fs::write(&applier_path, &applier_src).unwrap();
    let no_test_ids = root.join("apple/swift/NoTestIdentifiers.swift");
    let button_src = fs::read_to_string(root.join("apple/swift/Button.swift")).unwrap();
    let button_path = tmp.join("Button.swift");
    fs::write(&button_path, &button_src).unwrap();
    let native_app_src =
        fs::read_to_string(root.join("apple/swift/NativeAppearance.swift")).unwrap();
    let native_app_path = tmp.join("NativeAppearance.swift");
    fs::write(&native_app_path, &native_app_src).unwrap();
    let text_style_path = root.join("apple/swift/TextStyle.swift");
    let button_symbol_src =
        fs::read_to_string(root.join("apple/image-pipeline/ButtonSymbol.swift")).unwrap();
    let button_symbol_path = tmp.join("ButtonSymbol.swift");
    fs::write(&button_symbol_path, &button_symbol_src).unwrap();
    let glass_src = fs::read_to_string(root.join("apple/glass/GlassHost.swift")).unwrap();
    let glass_path = tmp.join("GlassHost.swift");
    fs::write(&glass_path, &glass_src).unwrap();
    let button_config_path = root.join("apple/glass/ButtonConfiguration.swift");
    let hatch_host_path = root.join("apple/native-views/HatchHost.swift");
    let hatch_provider_path = root.join("apple/native-views/ExactHatchProvider.swift");
    let native_providers_path = root.join("apple/native-views/NativeProviders.swift");
    let app_modules_path = root.join("modules/apple-runtime/ExactAppModules.swift");
    let probe_path = root.join("apple/tool/tests/navigation/FoldButtonHatchProbe.swift");

    let hatch_stubs_c = tmp.join("hatch_fold_stubs.c");
    fs::write(
        &hatch_stubs_c,
        r#"#include <stddef.h>
#include <stdint.h>
extern const uint8_t *exact_fold_side_text(const void *raw, uint32_t table, uint64_t key, size_t *count);
const uint8_t *exact_snapshot_side_text(const void *raw, uint32_t table, uint64_t key, size_t *count) {
  return exact_fold_side_text(raw, table, key, count);
}
const void *exact_snapshot_row(const void *raw, uint32_t table, uint64_t key) {
  (void)raw; (void)table; (void)key;
  return NULL;
}
void exact_session_free(void *raw) { (void)raw; }
"#,
    )
    .unwrap();
    let hatch_stubs_o = tmp.join("hatch_fold_stubs.o");
    let cc = std::process::Command::new("xcrun")
        .args([
            "--sdk",
            "iphonesimulator",
            "clang",
            "-c",
            "-target",
            triple,
            "-isysroot",
            sdk,
            hatch_stubs_c.to_str().unwrap(),
            "-o",
            hatch_stubs_o.to_str().unwrap(),
        ])
        .output()
        .expect("clang hatch_fold_stubs.c");
    assert!(
        cc.status.success(),
        "clang hatch_fold_stubs.c failed:\n{}",
        String::from_utf8_lossy(&cc.stderr)
    );

    let links_path = tmp.join("FoldButtonHatchLinks.swift");
    let extents = scroll_methods();
    let fold_hooks = exact_apple_tool::build::emit_fold_hooks(true, false);
    let hatch_hooks = exact_apple_tool::build::native_views::HATCH_HOOKS;
    fs::write(
        &links_path,
        format!(
            "{fold_hooks}\n{hatch_hooks}\n\
             @MainActor @inline(__always) func syncLinkedFaces(_ view: SessionView, _ id: UInt32) {{ view.syncMaterialFace(id) }}\n\
             {extents}\n"
        ),
    )
    .unwrap();

    let compile = |applier: &Path, button: &Path, button_symbol: &Path, out: &Path| {
        let mut args = vec![
            "--sdk".to_owned(),
            "iphonesimulator".to_owned(),
            "swiftc".to_owned(),
            "-parse-as-library".to_owned(),
            "-sdk".to_owned(),
            sdk.to_owned(),
            "-target".to_owned(),
            triple.to_owned(),
            "-swift-version".to_owned(),
            "5".to_owned(),
            "-D".to_owned(),
            "SCROLL".to_owned(),
            "-D".to_owned(),
            "BUTTON".to_owned(),
            "-D".to_owned(),
            "IMAGES".to_owned(),
            "-D".to_owned(),
            "TEXT_STYLES".to_owned(),
            "-D".to_owned(),
            "VISUAL_STYLE".to_owned(),
            "-Xcc".to_owned(),
            "-DNATIVE_HINTS".to_owned(),
            "-I".to_owned(),
            tmp.to_str().unwrap().to_owned(),
            "-I".to_owned(),
            root.join("apple/include").to_str().unwrap().to_owned(),
            "-import-objc-header".to_owned(),
            tmp.join("ProbeBridge.h").to_str().unwrap().to_owned(),
        ];
        let clock = probe_path.with_file_name("FoldClock.swift");
        for file in [
            clock.as_path(),
            applier,
            mount_path.as_path(),
            fold_path,
            links_path.as_path(),
            no_test_ids.as_path(),
            button,
            native_app_path.as_path(),
            text_style_path.as_path(),
            button_symbol,
            glass_path.as_path(),
            button_config_path.as_path(),
            app_modules_path.as_path(),
            native_providers_path.as_path(),
            hatch_provider_path.as_path(),
            hatch_host_path.as_path(),
            probe_path.as_path(),
        ] {
            args.push(file.to_str().unwrap().to_owned());
        }
        args.push(tmp.join("stubs.o").to_str().unwrap().to_owned());
        args.push(hatch_stubs_o.to_str().unwrap().to_owned());
        args.push("-o".to_owned());
        args.push(out.to_str().unwrap().to_owned());
        let res = std::process::Command::new("xcrun")
            .args(&args)
            .output()
            .expect("run swiftc");
        assert!(
            res.status.success(),
            "FoldButtonHatchProbe swiftc failed:\n{}",
            String::from_utf8_lossy(&res.stderr)
        );
    };

    let base_bin = tmp.join("fold_button_hatch_probe");
    compile(&applier_path, &button_path, &button_symbol_path, &base_bin);

    let mut seeds = Vec::new();
    for (name, old, new, expected) in [
        (
            "fold_button_idempotent",
            "if button.configuration != nil, button.faceSignature == signature { return }",
            "if false { return }",
            "unchanged fold re-ran hatch update",
        ),
        (
            "fold_button_hatch_invalidate",
            "    invalidateHatchFace(self, id)",
            "",
            "title change must re-layer hatch once",
        ),
    ] {
        assert_eq!(
            button_src.matches(old).count(),
            1,
            "missing Button W1 anchor {old:?}"
        );
        let seed_path = tmp.join(format!("{name}.swift"));
        fs::write(&seed_path, button_src.replacen(old, new, 1)).unwrap();
        let out = tmp.join(name);
        compile(&applier_path, &seed_path, &button_symbol_path, &out);
        seeds.push((out, expected, false));
    }

    for (name, old, new, expected) in [
        (
            "fold_button_symbol_idempotent",
            "if button.symbolKey == key, button.symbolImage != nil { return false }",
            "if false { return false }",
            "unchanged fold reloaded button symbols",
        ),
        (
            "fold_button_symbol_legibility",
            "traits.legibilityWeight",
            ".unspecified",
            "legibilityWeight change must reload button symbol",
        ),
        (
            "fold_button_symbol_direction",
            "traits.layoutDirection",
            ".unspecified",
            "layoutDirection change must reload button symbol",
        ),
    ] {
        assert_eq!(
            button_symbol_src.matches(old).count(),
            1,
            "missing ButtonSymbol W1 anchor {old:?}"
        );
        let seed_path = tmp.join(format!("{name}.swift"));
        fs::write(&seed_path, button_symbol_src.replacen(old, new, 1)).unwrap();
        let out = tmp.join(name);
        compile(&applier_path, &button_path, &seed_path, &out);
        seeds.push((out, expected, false));
    }

    let anim_old =
        "applyFoldLayout(self, enabled: prevAnim && !whole, frames: frames, replaced: replacedSet) {";
    assert_eq!(
        applier_src.matches(anim_old).count(),
        1,
        "missing ApplierApply fold layout anchor"
    );
    let anim_seed = tmp.join("fold_button_bypass_fold_layout.swift");
    fs::write(&anim_seed, applier_src.replacen(anim_old, "do {", 1)).unwrap();
    let anim_out = tmp.join("fold_button_bypass_fold_layout");
    compile(&anim_seed, &button_path, &button_symbol_path, &anim_out);
    seeds.push((
        anim_out,
        "stacked button never displayed intermediate presentation width during fold",
        true,
    ));

    (base_bin, seeds)
}
