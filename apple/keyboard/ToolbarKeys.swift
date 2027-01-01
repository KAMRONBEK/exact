import UIKit

extension SceneRole {
  var pageToolbar: Bool { self == .toolbar }
}

extension FocusGroup {
  func toolbarArrow(_ scene: Snapshot, _ key: String?, _ at: Around, _ runsLeft: () -> Bool)
    -> FocusStop?
  {
    let authored: ExactSceneAuthored? = scene.row(id, .authored)
    let vertical = (authored?.state ?? 0) & SceneState.vertical != 0
    let forward: Bool
    switch key {
    case UIKeyCommand.inputUpArrow where vertical: forward = false
    case UIKeyCommand.inputDownArrow where vertical: forward = true
    case UIKeyCommand.inputLeftArrow where !vertical: forward = runsLeft()
    case UIKeyCommand.inputRightArrow where !vertical: forward = !runsLeft()
    default: return nil
    }
    return forward ? at.after.first ?? at.before.last : at.before.first ?? at.after.last
  }
}
