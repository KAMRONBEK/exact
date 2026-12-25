import UIKit

// Without appearance support the base tier omits boxes, including a label around a plain field.
@MainActor func hasControlLabel(_ view: SessionView, _ node: ExactSceneNode) -> Bool {
  node.kind == SceneKind.box.rawValue && selectedViewType(view, node) != nil
}

/// A direct hit goes to the nested control. Only the rest of the label forwards a tap.
final class SceneControlLabel: PlatformControl {
  override init(frame: CGRect) {
    super.init(frame: frame)
    addTarget(self, action: #selector(activate), for: .touchUpInside)
  }

  required init?(coder: NSCoder) { fatalError() }

  @objc private func activate() {
    var pending = subviews
    while let child = pending.popLast() {
      if child.isHidden || !child.isUserInteractionEnabled { continue }
      if let control = child as? UIControl, !control.isEnabled { return }
      if let toggle = child as? UISwitch {
        toggle.setOn(!toggle.isOn, animated: true)
        toggle.sendActions(for: .valueChanged)
        toggle.sendActions(for: .touchUpInside)
        return
      }
      if let button = child as? UIButton {
        if #available(iOS 17.4, *) {
          button.performPrimaryAction()
        } else {
          _ = button.accessibilityActivate()
        }
        return
      }
      if let field = child as? UITextField {
        if let host = field.delegate as? SessionView,
          let node = host.snapshot?.node(UInt32(field.tag)),
          node.flags & SceneFlag.fieldReadonly == 0
        {
          field.becomeFirstResponder()
        }
        return
      }
      if let area = child as? UITextView {
        if area.isEditable { area.becomeFirstResponder() }
        return
      }
      pending += child.subviews
    }
  }
}
