import AppKit

final class MacListPlacement: AppliedPlacement {
  enum DeferredEnd { case none, held, left }
  var end = DeferredEnd.none
  var visible = ShownRows()
  var atStart = false
}

/// The host's side of a windowed list's placement (LLP 1172.002.001 D2, D3). A
/// displacement applies and is answered in the frame that shows its scene, also while
/// the reader moves the list. An end waits for rest.
extension SceneScrollView {
  /// The first spacer or row starts at the resolved top padding.
  func listTop(_ snapshot: Snapshot) -> CGFloat {
    CGFloat(snapshot.firstChild(nodeId).flatMap { snapshot.node($0) }?.y ?? 0)
  }

  /// Note the rows on screen before a revision that carries a displacement.
  func captureRows(for row: ListPlacementRow) {
    guard let snapshot = host?.snapshot, let placement, row.sequence > placement.sequence,
      !placement.placesEnd(row)
    else { return }
    let (clip, top) = (contentView, listTop(snapshot))
    let start = clip.scrollPosition.y
    let end = start + clip.bounds.height - clip.contentInsets.top - clip.contentInsets.bottom
    placement.atStart = start <= top
    placement.visible.capture(
      snapshot, nodeId, from: Float(start), to: Float(end), origin: Float(top))
  }

  func takePlacement(resting: Bool = false, leavingEnd: Bool? = nil) -> (shift: CGFloat, end: Bool)
  {
    guard let state = placement, state.generation == nodeGeneration else { return (0, false) }
    if resting && state.gesture {
      state.gesture = false
      answerPlacement(state.gestureAnswer, rests: true)
    }
    defer {
      state.visible.clear()
      state.atStart = false
    }
    guard let snapshot = host?.snapshot, let row = appListPlacementRow(snapshot, nodeId),
      row.sequence > state.sequence
    else {
      state.end = .none
      return (0, false)
    }
    let waits = isLiveScrolling && !resting && leavingEnd == nil && state.placesEnd(row)
    guard
      let placed = state.take(row, live: waits, leavingEnd: leavingEnd ?? (state.end == .left))
    else {
      if state.end == .none { state.end = .held }
      return (0, false)
    }
    state.end = .none
    let axis = mainAxis()
    answerPlacement(
      placed.answer,
      after: host?.owesMovement(self) == true ? (axis.offset, axis.maximum) : nil)
    // Core keeps a reader at the start there, unless it knew of a movement away.
    guard !placed.end, !placed.answer.cancelled, !state.atStart || placed.shift != 0 else {
      return (0, placed.end)
    }
    let moved = state.visible.movement(snapshot, origin: Float(listTop(snapshot)))
    return (CGFloat(moved ?? placed.shift), false)
  }

  /// A movement of the reader begins an input epoch for its list.
  @discardableResult func beginScrollGesture(live: Bool = true) -> Bool {
    if live {
      isLiveScrolling = true
      movementNoticed = false
    }
    guard listAnchor != nil, let state = placement, state.generation == nodeGeneration else {
      return false
    }
    state.beginGesture(live: live)
    state.end = .none
    answerPlacement(state.gestureAnswer)
    return true
  }

  /// A key or an accessibility action moves the list in one step.
  func endMovement() {
    movementNoticed = false
    guard let state = placement, !state.gesture, state.generation == nodeGeneration else { return }
    answerPlacement(state.gestureAnswer, rests: true)
  }

  /// Answer after acceptance of the revision, before reporting the clip it moved.
  private func answerPlacement(
    _ reply: AppliedPlacement.Answer, rests: Bool = false,
    after step: (offset: Double, maximum: Double)? = nil
  ) {
    host?.scrollReports.answers.append(
      MacPlacementAnswer(view: self, node: nodeId, reply: reply, rests: rests, step: step))
    host?.armMacScrollFlush()
  }
}
