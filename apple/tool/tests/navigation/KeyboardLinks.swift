import UIKit

@MainActor func reorderCredit(_ owner: SessionView, _ id: UInt32) -> UIEdgeInsets {
  owner.scrollInsets.applied[id]?.credit ?? .zero
}
@MainActor @inline(__always) func prepareKeyboardHost(_ screen: ScreenController) {
  KeyboardHost.ensure(on: screen) { view in
    view.rested.append(FoldHost.sampleKeyboardHeight(of: view))
  }
}
@MainActor @inline(__always) func recordKeyboardLayout(
  _ screen: ScreenController, _ base: CGRect, _ minY: CGFloat?
) {
  KeyboardHost.recordLayout(on: screen, base: base, minY: minY)
}
@MainActor @inline(__always) func observedKeyboardOverlap(_ host: UIView) -> CGRect? {
  KeyboardHost.overlapRect(in: host)
}
