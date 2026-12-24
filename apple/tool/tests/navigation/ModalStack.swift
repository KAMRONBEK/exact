import UIKit

enum SceneTable: UInt32 { case paintorder = 1 }

struct ExactSceneHeader {
  var session: UInt64 = 7
  var revision: UInt64 = 1
  var generation: UInt32 = 1
  var whole: UInt32 = 0
}
typealias ExactSceneAcknowledgement = ExactSceneHeader
struct ExactSceneEntry {
  var visit: UInt64 = 0
  var node: UInt32 = 0
  var outlet: UInt32 = 0
  var order: UInt32 = 0
  var presentation: UInt32 = 0
  var route: UInt32 = 0
  var modal_group: UInt32 = 0
  var column: UInt32 = 0
  var backGuarded: Bool = false
  var stackOrder: UInt32 { order }
}

func settleBarSelection(_: SessionView, _: Bool) {}
func exact_session_traverse(
  _: UnsafeMutableRawPointer?, _: ExactSceneAcknowledgement, _: UInt32, _: UInt64, _: UInt64
) -> Bool { true }
