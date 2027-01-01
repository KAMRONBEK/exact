import UIKit

extension SessionView {
  // Concrete overloads are linked only for the commands the plan uses.
  @inline(__always) private func holdSheetSelection<T>(_: T, _: UInt32, _: Set<UInt32>) -> Int? {
    nil
  }
  @inline(__always) private func applyEditorCommand<T>(_: T, _: UInt32) {}
  @inline(__always) private func applyWindowScheme<T>(_ argument: T) {}
  @inline(__always) private func replaceTextCommand<T>(_ batch: T) -> Bool { false }
  @inline(__always) private func openURLCommand<T>(_ batch: T) {}
  @inline(__always) private func showPicker<T>(_: T) {}
  @inline(__always) private func selectRange<T, U>(_: T, _: U) {}
  @inline(__always) private func commitRange<T>(_: T) {}
  @inline(__always) private func revealElement<T>(_ batch: T) {}
  @inline(__always) private func followReveal<T>(_ batch: T) -> Bool { false }
  @inline(__always) private func seekAudio<T>(_ batch: T) {}
  @inline(__always) private func seekVideo<T>(_ batch: T) {}
  @inline(__always) private func floatVideo<T>(_: T?) {}
  @inline(__always) private func openEditorFind<T>(_: T) -> Bool { false }
  @inline(__always) private func documentCommand<T>(_: UInt32, _: T) {}

  @inline(__always) private func takeFinalBlur<T>(_: inout T) -> UInt32? { nil }

  func finishFieldCommands(
    _ owner: UnsafeMutableRawPointer, _ ack: ExactSceneAcknowledgement,
    pending: ArraySlice<(UInt32, UInt32)>?, blur: inout UInt32?
  ) -> Bool {
    guard session == owner else { return false }
    var commands = pending ?? fieldCommands(owner, ack)
    blur = takeFinalBlur(&commands)
    return applyFieldCommands(owner, commands) || blur != nil
  }

  @discardableResult func applyFocusCommand(_ kind: UInt32, _ argument: UInt32) -> Bool {
    cancelSheetSelection(self)
    applyEditorCommand(kind, argument)
    applySurfaceCommand(self, kind, argument)
    if kind == 2 { return focusControlCommand(self, argument) }
    // An explicit blur ends the visit even if another command immediately takes focus.
    if kind == 3 { settleFocusLoss(self) }
    return true
  }

  @discardableResult
  func applyFieldCommands(_ owner: UnsafeMutableRawPointer, _ ack: ExactSceneAcknowledgement?)
    -> Bool
  {
    guard session == owner else { return false }
    return applyFieldCommands(owner, fieldCommands(owner, ack))
  }

  func fieldCommands(_ owner: UnsafeMutableRawPointer, _ ack: ExactSceneAcknowledgement?)
    -> ArraySlice<(UInt32, UInt32)>
  {
    // Responder changes may reenter the host. Finish borrowing Core first.
    var commands: [(UInt32, UInt32)] = []
    let receive: @convention(c) (UnsafeMutableRawPointer?, UInt32, UInt32) -> Void = {
      $0!.assumingMemoryBound(to: [(UInt32, UInt32)].self).pointee.append(($1, $2))
    }
    _ = withUnsafeMutablePointer(to: &commands) { buffer in
      if var ack { return acknowledgeFieldCommands(owner, &ack, buffer, receive) }
      return takeFieldCommands(owner, buffer, receive)
    }
    return commands[...]
  }

  func applyFieldCommands(
    _ owner: UnsafeMutableRawPointer, _ commands: ArraySlice<(UInt32, UInt32)>
  )
    -> Bool
  {
    if restartWindow(self, commands) { return true }
    var sharing = shareCommands(self)
    var previews = previewCommands(self)
    var explicit = false
    var start = commands.startIndex
    let unsettled = unsettledFields(self)
    for index in commands.indices where index >= start {
      let (kind, argument) = commands[index]
      guard session == owner else { return true }
      let batch = commands[start...index]
      switch kind {
      case 112, 113: motionCommand(self, kind, argument)
      case 122...129: canvasCommand(self, kind, argument)
      case 1: applyWindowScheme(argument)
      case 136: explicit = focusChoiceCommand(self, argument) || explicit
      case 2, 3, 60:
        if kind == 2, let end = holdSheetSelection(commands[(index + 1)...], argument, unsettled) {
          explicit = true
          start = end
          continue
        }
        explicit = applyFocusCommand(kind, argument) || explicit
      case 16...47, 56, 101, Float.leastNormalMagnitude.bitPattern...:
        if !followReveal(batch) { revealElement(batch) }
      case 65:
        if replaceTextCommand(batch) {
          cancelSheetSelection(self)
          explicit = true
        }
      case 66: clearDocumentSelection(self)
      case 73: selectRange(batch, unsettled)
      case 48...52, 54, 55, 57, 58, 61...64, 67...72, 80, 81, 90...97, 100, 102: continue
      case 59: openURLCommand(batch)
      case 106: flashIndicators(self, argument)
      case 107, 108: continue
      case 109: showPicker(batch)
      case 98: commitRange(batch)
      case 84, 85: floatVideo(kind == 84 ? argument : nil)
      case 103 where openEditorFind(argument):
        cancelSheetSelection(self)
        explicit = true
      case 89, 103: documentCommand(kind, argument)
      case 82:
        seekAudio(batch)
        seekVideo(batch)
      default:
        if !previews.consume(self, kind, argument) { sharing.apply(self, kind, argument) }
      }
      start = index + 1
    }
    return explicit
  }
}

@inline(__always) private func clearDocumentSelection(_: some UIView) {}

@inline(__always) private func unsettledFields(_: some UIView) -> Set<UInt32> { [] }

@inline(__always) private func settleFocusLoss<T>(_: T) {}

@inline(__always) private func applySurfaceCommand(_: some UIView, _: UInt32, _: UInt32) {}

@inline(__always) private func focusChoiceCommand(_: some UIView, _: UInt32) -> Bool { false }

@inline(__always) private func focusControlCommand(_: some UIView, _: UInt32) -> Bool { true }

@inline(__always) private func flashIndicators<T>(_: T, _: UInt32) {}

private struct NoFilePreviews {
  @inline(__always) func consume(_: SessionView, _: UInt32, _: UInt32) -> Bool { false }
}

@inline(__always) private func previewCommands<T: UIView>(_: T) -> NoFilePreviews { .init() }

private struct NoShareCommands {
  @inline(__always) func apply(_: SessionView, _: UInt32, _: UInt32) {}
}

@inline(__always) private func shareCommands<T: UIView>(_: T) -> NoShareCommands { .init() }

@inline(__always) private func canvasCommand(_: some UIView, _: UInt32, _: UInt32) {}
@inline(__always) private func motionCommand(_: some UIView, _: UInt32, _: UInt32) {}

@inline(__always) private func restartWindow<T>(_: some UIView, _: T) -> Bool { false }

@inline(__always) private func cancelSheetSelection(_: some UIView) {}
