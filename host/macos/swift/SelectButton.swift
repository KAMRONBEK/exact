final class MacSelectButton: NSPopUpButton {
  override var canBecomeKeyView: Bool { isMacTabStop || super.canBecomeKeyView }

  private func present() -> Bool { (superview as? SceneSelectView)?.present() ?? false }

  override func mouseDown(with event: NSEvent) {
    if !present() { super.mouseDown(with: event) }
  }

  override func performClick(_ sender: Any?) {
    if !present() { super.performClick(sender) }
  }

  override func keyDown(with event: NSEvent) {
    if [36, 49, 76, 125, 126].contains(event.keyCode),
      event.modifierFlags.intersection([.command, .control]).isEmpty, present()
    {
      return
    }
    super.keyDown(with: event)
  }

  override func accessibilityPerformPress() -> Bool {
    present() || super.accessibilityPerformPress()
  }
}
