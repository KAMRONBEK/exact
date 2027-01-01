import UIKit

enum SceneTable: UInt32 { case pointertarget, transform, effect }
struct SceneRevision {
  struct Row { var node: UInt32 }
  struct Removal { var table: UInt32, key: UInt64 }
  var pointer_targets: [Row] = []
  var effects: [Row] = []
  var removals: [Removal] = []
}
struct ExactScenePointerTarget { var down = 1, motion = 1, up = 1 }
struct ExactSceneEffect { var interactive = 1 }
struct ExactSceneTransform { var touch_action = 0 }
struct NativeTarget {}
enum SceneNativeEvent { case pointerdown, pointerup, pointermove, pointercancel }
enum SceneFlag { static let disabled = 1 }
final class Snapshot {
  struct Node { let flags = 0 }
  func node(_ id: UInt32) -> Node? { Node() }
  func inert(_ id: UInt32) -> Bool { false }
  var pointer = ExactScenePointerTarget()
  var effect = ExactSceneEffect()
  func nativeTarget(_ id: UInt32) -> NativeTarget? { NativeTarget() }
  func row<T>(_ id: UInt32, _ table: SceneTable) -> T? {
    switch table {
    case .pointertarget: return pointer as? T
    case .effect: return effect as? T
    case .transform: return ExactSceneTransform() as? T
    }
  }
}
class SessionView: UIView {
  var views: [UInt32: UIView] = [:]
  var events: [SceneNativeEvent] = []
  var interruptOnMove = false
  var payloads: [String] = []
  var snapshot: Snapshot? = Snapshot()
  func nativeInput(_ target: NativeTarget, _ event: SceneNativeEvent, value: String) {
    events.append(event)
    payloads.append(value)
    if interruptOnMove && event == .pointermove { interruptPointer(self) }
  }
}
class Finger: UITouch {
  var hit: UIView!
  var point = CGPoint.zero
  var time = 0.0
  override var majorRadius: CGFloat { 6.25 }
  override var timestamp: TimeInterval { time }
  override func preciseLocation(in view: UIView?) -> CGPoint { point }
  override var view: UIView? { hit }
  override func location(in view: UIView?) -> CGPoint { .zero }
}
class History: UIEvent {
  var points: [UITouch] = []
  var held: UIKeyModifierFlags = [.shift, .alphaShift]
  override var modifierFlags: UIKeyModifierFlags { held }
  override func coalescedTouches(for touch: UITouch) -> [UITouch]? { points }
}
