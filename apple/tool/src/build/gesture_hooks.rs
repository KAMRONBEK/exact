//! Gesture commit selection and C declarations for the Apple bridge.

use super::{LayoutPan, SwiftSource};
use crate::build::{core_product::Selected, prebuilt::Recipe};

/// C header declarations for the opt-in hybrid gesture bridge (`exact-apple-session --features gestures`).
pub const GESTURE_BRIDGE_C_HEADER: &str = "\
typedef void (*ExactGestureCommitEmit)(void *, uint64_t, uint32_t, const uint8_t *, size_t);\n\
typedef void (*ExactReorderShiftEmit)(void *, uint64_t, double, double);\n\
typedef void (*ExactReorderOffsetEmit)(void *, uint64_t, double);\n\
typedef void (*ExactReorderTargetEmit)(void *, uint64_t, const uint8_t *, size_t);\n\
typedef bool (*ExactReorderListQuery)(void *, uint32_t, double *);\n\
typedef void (*ExactReorderHandleEmit)(void *, uint32_t, bool);\n\
typedef void (*ExactReorderVisit)(const void *, void *, ExactReorderRowEmit);\n\
void *exact_gesture_session_create(void);\n\
void exact_gesture_set_still(void *, bool);\n\
void exact_gesture_session_free(void *);\n\
typedef struct { uint32_t primary; bool photo; bool pinch; bool pressOnly; bool handoff; double minimum; } ExactGestureRegistration;\n\
ExactGestureRegistration exact_gesture_register_dsl(void *, uint64_t, const uint8_t *, size_t);\n\
bool exact_gesture_retune(void *, uint64_t, const uint8_t *, size_t, const uint8_t *, size_t);\n\
uint32_t exact_gesture_scroll_arbitration(void *, uint32_t, uint32_t);\n\
bool exact_gesture_node_failed(void *, uint64_t);\n\
uint32_t exact_gesture_step_pointer(void *, uint32_t, uint32_t, double, double, double, double, double, const uint64_t *, size_t);\n\
uint32_t exact_gesture_advance(void *, double);\n\
double exact_gesture_next_deadline(void *);\n\
double exact_gesture_swipe_percent(void *, uint64_t, double);\n\
void exact_gesture_measure(void *, uint64_t, double);\n\
void exact_gesture_detach_node(void *, uint64_t);\n\
void exact_gesture_unregister_node(void *, uint64_t);\n\
size_t exact_gesture_take_haptics(void *, uint32_t *, size_t);\n\
size_t exact_gesture_take_commits(void *, void *, ExactGestureCommitEmit);\n\
bool exact_gesture_set_transitions(void *, uint64_t, const ExactSceneTransform *);\n\
bool exact_gesture_observe_style(void *, uint64_t, uint32_t, double, double, double);\n\
bool exact_gesture_sample_transform(void *, uint64_t, double, double *);\n\
bool exact_gesture_reorder_sync_snapshot(void *, const void *, ExactReorderVisit, double, void *, ExactReorderListQuery, ExactReorderHandleEmit);\n\
uint32_t exact_gesture_reorder_step_pointer(void *, uint32_t, uint32_t, double, double, double, const uint64_t *, size_t, void *, ExactReorderListQuery);\n\
bool exact_gesture_reorder_refresh(void *, double, uint64_t, void *, ExactReorderListQuery);\n\
void exact_gesture_reorder_reject_hold(void *, double);\n\
void exact_gesture_reorder_cancel(void *, double);\n\
bool exact_gesture_reorder_autoscroll(void *, uint64_t *, uint32_t *, double *);\n\
bool exact_gesture_reorder_lifted(void *, double, uint64_t *, double *);\n\
bool exact_gesture_reorder_sibling_offsets(void *, double, void *, ExactReorderShiftEmit);\n\
void exact_gesture_reorder_companions(void *, void *, ExactReorderOffsetEmit);\n\
uint32_t exact_gesture_reorder_available_actions(void *, uint64_t, void *, ExactReorderTargetEmit);\n\
bool exact_gesture_reorder_step_action(void *, uint64_t, uint32_t, uint64_t, double);\n";

pub(in crate::build) fn needs_gesture_cues(plan: &exact_plan::Plan) -> bool {
    exact_apple_stamp::gesture::needs_reorder(plan)
        || exact_core_plan::presentation::gesture_cues(plan)
}

impl super::SwiftHooks {
    pub(in crate::build) fn scroll_policy(
        &self,
        plan: &exact_plan::Plan,
        other: bool,
        files: &mut Vec<std::path::PathBuf>,
        swift: &mut String,
    ) {
        use super::SwiftFiles;
        use exact_core_plan::BindingKey;
        files.swift(self.transform, "transform/PanDirections");
        let scroll = other
            || self.gestures
            || self.layout_pan.is_some()
            || self.transform
                && plan.bindings.iter().any(|b| {
                    b.is_style(exact_schema::StyleId::TouchAction)
                        && b.direct_text(plan)
                            .and_then(exact_core_plan::presentation::open_pans)
                            .is_some_and(|open| !matches!(open, 0 | 3 | 12 | 15))
                });
        files.swift(scroll, "swift/GestureScroll");
        swift.when(self.transform && !scroll, "@inline(__always) func hasInnerScroll(_: UIView?, _: UIView?, _: UInt32) -> Bool { false }\n");
    }

    pub(in crate::build) fn select_gestures(
        &mut self,
        plan: &exact_plan::Plan,
        own: &Selected,
        resident: Option<&Recipe>,
    ) {
        let template = own.is_dynamic_core() || resident.is_some_and(|recipe| recipe.live);
        // A UIKit session can open a reorderable list after linking its text-only seed.
        let shared_input = own.is_dynamic_core() || resident.is_some_and(|r| !r.kind.draws());
        self.gestures = shared_input || super::needs_gesture_bridge(plan);
        self.gesture_commits = shared_input || plan_uses_gesture_commits(plan);
        self.tap_positions = template || plan.uses_tap_positions();
        self.gesture_cues = shared_input || needs_gesture_cues(plan);
        self.changes_swipes = template || exact_core_plan::presentation::changes_swipes(plan);
        self.percent_knees = template || exact_core_plan::presentation::percent_knees(plan);
        self.layout_pan = if shared_input {
            Some(LayoutPan {
                axis: true,
                disabled_boundary: true,
                selection: true,
            })
        } else {
            super::layout_pan(plan)
        };
    }
}

/// Commit handlers need native input even when no other control uses it (LLP 1215.003 D1, LLP 1215.004).
pub fn plan_uses_gesture_commits(plan: &exact_plan::Plan) -> bool {
    plan.handlers.iter().any(|h| is_gesture_commit(h.event))
}

pub fn is_gesture_commit(event: exact_plan::EventKind) -> bool {
    use exact_plan::EventKind;
    matches!(
        event,
        EventKind::Pan
            | EventKind::Swiperight
            | EventKind::Swipeleft
            | EventKind::Detentrelease
            | EventKind::Heightrelease
            | EventKind::Transformrelease
            | EventKind::Transformgeometry
            | EventKind::Longpress
            | EventKind::Dblclick
            | EventKind::Pancancel
            | EventKind::Pinch
            | EventKind::Pinchrelease
            | EventKind::Panrelease
            | EventKind::Reorderdrop
    )
}

// A layout pan delivers its own release and cancellation through native input.
pub(crate) fn bridge_events<'a>(
    plan: &'a exact_plan::Plan,
    node: &'a exact_plan::NodesRow,
) -> impl Iterator<Item = exact_plan::EventKind> + 'a {
    use exact_plan::EventKind::{Pan, Pancancel, Panrelease};
    let direct = exact_core_plan::handles(plan, node, Pan);
    node.handlers
        .iter()
        .map(move |id| plan.handler(id).event)
        .filter(move |&event| {
            is_gesture_commit(event) && !(direct && matches!(event, Pan | Pancancel | Panrelease))
        })
}

pub(super) fn emit_face(out: &mut String, transform: bool) {
    out.push_str(
        r#"  @MainActor func gestureFace(_ id: UInt32) {
    guard let view = views[id], let s = snapshot else { return }
    guard let row: ExactSceneGesture = s.row(id, .gesture) else {
      ExactGestureBridge.detach(view, returningTo: self)
      return
    }
"#,
    );
    out.when(transform, "    if row.target_depth == 0, row.style_mask & 7 != 0 {\n      TransformHost.attached(to: self)?.release(id)\n    }\n");
    out.push_str(
        r#"    let dsl = stringBytes { exact_snapshot_side_text(s.raw, SceneTable.gesture.rawValue, UInt64(id), $0) }
    ExactGestureBridge.sync(view, in: self, row: row, dsl: dsl)
  }
"#,
    );
}

pub(super) fn emit_host_hooks(out: &mut String, hooks: &super::SwiftHooks) {
    return_if!(!hooks.gestures);
    swift_sources! { out;
        hooks.gesture_cues => [r#"@MainActor func playGestureHaptic(_ kind: UInt32, in view: SessionView) {
  if let cue = HapticCue(gesture: kind) { HapticFeedback.forSession(view).play(cue, in: view) }
}
"#] else "@inline(__always) func playGestureHaptic(_: UInt32, in _: SessionView) {}\n";
        hooks.changes_swipes => ["let changesSwipes = true\n"] else "let changesSwipes = false\n";
        hooks.tap_positions => [r#"@MainActor func tapPositions(_ owner: ExactGestureBridge, _ touch: UITouch) -> [UInt64] {
  var rows: [UInt64] = []
  owner.forEachBridge { bridge in
    guard let target = bridge.view else { return }
    let p = touch.location(in: target)
    rows.append(bridge.nodeId)
    rows.append(Double(p.x - target.bounds.minX).bitPattern)
    rows.append(Double(p.y - target.bounds.minY).bitPattern)
  }
  return rows
}
"#] else "@inline(__always) func tapPositions(_: ExactGestureBridge, _: UITouch) -> [UInt64] { [] }\n";
        hooks.percent_knees => [r#"@MainActor func measureKnee(_ raw: UnsafeMutableRawPointer, _ bridge: ExactGestureBridge) {
  guard let view = bridge.view else { return }
  exact_gesture_measure(raw, bridge.nodeId, view.bounds.width)
}
"#] else "@inline(__always) func measureKnee(_: UnsafeMutableRawPointer, _: ExactGestureBridge) {}\n";
    }
    out.push_str("@MainActor @inline(__always) func syncGestureShadow(_ host: GestureSessionHost, _ node: UInt64, _ transform: CATransform3D) {\n");
    out.when(hooks.box_shadow, "  guard let id = UInt32(exactly: node) else { return }\n  host.sessionView?.syncBoxShadowTransform(id, transform)\n");
    out.push_str("}\n");
}

pub(super) fn emit_pan(out: &mut String, layout_pan: Option<LayoutPan>) {
    out.when(layout_pan.is_some_and(|p| !p.axis), "extension LayoutPan { @inline(__always) func scrollDirection(_ fallback: CGPoint) -> CGPoint { fallback } }\n");
    out.when(layout_pan.is_some_and(|p| !p.selection), "typealias PanSelection = ScrollPolicyPan\nextension LayoutPan {\n  @inline(__always) func captureSelection(at _: UIView?) {}\n  @inline(__always) var selecting: Bool { false }\n}\n");
    out.push_str("@MainActor func makePolicyPan(_ policy: UInt32, in host: SessionView, node: UInt32) -> ScrollPolicyPan {\n");
    if layout_pan.is_some() {
        out.push_str(
            r#"  if policy & 4 != 0, let generation = host.snapshot?.node(node)?.generation {
    return LayoutPan { [weak host] sample in
      guard let host, let target = host.snapshot?.nativeTarget(node),
            target.target.generation == generation else { return }
      switch sample {
      case .move(let point):
        host.nativeInput(target, .pan, value: "\(point.x),\(point.y)", reportError: false)
      case .release(let velocity):
        host.nativeInput(target, .panrelease, value: "\(velocity.x),\(velocity.y)", reportError: false)
      case .cancel:
        host.nativeInput(target, .pancancel, value: "", reportError: false)
      }
    }
  }
"#,
        );
    }
    out.push_str("  return ScrollPolicyPan(target: nil, action: nil)\n}\n");
}
