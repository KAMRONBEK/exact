//! Read the sparse table by type. Its number depends on the other tables in the archive.
pub fn emit_ios(
    plan: &exact_plan::Plan,
    companion: bool,
    reloadable: bool,
    header: &mut String,
    swift: &mut String,
) {
    let reports = reloadable || crate::selection::listens(plan, exact_plan::EventKind::Zoomend);
    emit(companion, header, swift);
    let prefix = if companion { "exact_images" } else { "exact" };
    *header += &format!(
        "const ExactScrollZoom *{prefix}_snapshot_zoom_settings(const void *, uint32_t);\n"
    );
    *swift += &format!(
        r#"
func zoomSettings(_ scene: Snapshot, _ id: UInt32) -> (CGFloat, CGPoint, Bool) {{
  guard let row = {prefix}_snapshot_zoom_settings(scene.raw, id)?.pointee else {{
    return (1, CGPoint(x: 0.5, y: 0.5), false)
  }}
  return (CGFloat(row.initial), CGPoint(x: CGFloat(row.center_x), y: CGFloat(row.center_y)), row.reports != 0)
}}
"#
    );
    if reports {
        *swift += r#"@MainActor func postZoom(_ host: SessionView, _ id: UInt32, _ value: String) {
  guard let target = host.snapshot?.nativeTarget(id) else { return }
  host.nativeInput(target, .zoomend, value: value)
}
"#;
    } else {
        *swift += "func postZoom(_: SessionView, _: UInt32, _: String) {}\n";
    }
}

pub fn emit(companion: bool, header: &mut String, swift: &mut String) {
    let prefix = if companion { "exact_images" } else { "exact" };
    *header += &format!(
        "typedef struct {{ uint32_t node; float max, initial, center_x, center_y; uint32_t reports; }} ExactScrollZoom;\n\
         const ExactScrollZoom *{prefix}_revision_scroll_zooms(const void *, size_t *);\n\
         float {prefix}_snapshot_scroll_zoom(const void *, uint32_t);\n"
    );
    *swift += &format!(
        r#"
func zoomLimit(_ scene: Snapshot, _ id: UInt32) -> CGFloat {{
  CGFloat({prefix}_snapshot_scroll_zoom(scene.raw, id))
}}
func zoomChild(_ scene: Snapshot, _ id: UInt32) -> Bool {{
  guard let parent = UInt32(exactly: scene.parent(id)) else {{ return false }}
  return zoomLimit(scene, parent) > 0
}}
func zoomChanges(_ revision: Revision, _ scene: Snapshot, _ changed: Set<UInt32>) -> Set<UInt32> {{
  var count = 0
  let rows = {prefix}_revision_scroll_zooms(revision.raw, &count)
  // A removed row leaves its owner in changed with a limit of zero.
  var ids = changed
  ids.formUnion(UnsafeBufferPointer(start: rows, count: count).lazy.map(\.node))
  for id in changed {{
    if let parent = UInt32(exactly: scene.parent(id)), zoomLimit(scene, parent) > 0 {{
      ids.insert(parent)
    }}
  }}
  return ids
}}
"#
    );
}

pub const DOUBLE_TAP: &str = r#"func zoomDoubleTap(_ scene: Snapshot, _ id: UInt32) -> Bool {
  let transform: ExactSceneTransform? = scene.row(id, .transform)
  return (transform?.touch_action ?? 0) & 32 == 0
}
"#;

#[test]
fn zoomend_links_the_snapshot_and_native_input_only_when_needed() {
    use super::captured_inputs::{add_event_sources, CapturedInputs};
    use crate::selection;
    for (listener, reloadable) in [(false, false), (false, true), (true, false)] {
        let handler = if listener { " zoomend=save" } else { "" };
        let plan = contract::compile(&format!(
            r#"component App:
  state scale = 1
  action save(z: number, x: number, y: number):
    scale = z
  view:
    scroll height=200 -exact-max-zoom=4{handler}:
      column height=200
"#
        ))
        .unwrap();
        assert_eq!(selection::reports(&plan), listener);
        assert_eq!(selection::shared_native_hints(&plan), listener);
        assert_eq!(
            CapturedInputs::for_plan(&plan, false, true, false, false)
                .unwrap()
                .shown,
            listener
        );
        assert_eq!(
            add_event_sources(&mut vec![], &plan, false, false, false),
            listener
        );
        let embedded = super::native_session::Host::default()
            .appearance()
            .scroll()
            .native_hints()
            .row_recycle()
            .reports()
            .emit(&plan)
            .unwrap();
        assert!(embedded.swift.contains("exact_snapshot_zoom_settings"));
        assert_eq!(
            embedded.swift.contains("host.nativeInput(target, .zoomend"),
            listener
        );
        let mut header = String::new();
        let mut swift = String::new();
        emit_ios(&plan, true, reloadable, &mut header, &mut swift);
        assert!(header.contains("exact_images_snapshot_zoom_settings"));
        assert!(swift.contains("exact_images_snapshot_zoom_settings"));
        assert_eq!(
            swift.contains("host.nativeInput(target, .zoomend"),
            listener || reloadable
        );
    }
}
